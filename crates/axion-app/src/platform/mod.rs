//! Desktop integration that is specific to the display server. Wayland and X11 live in the
//! Linux modules; other systems get the small stubs below until their own implementations land
//! (Windows: see the status log in docs/roadmap.md).

#[cfg(target_os = "linux")]
pub mod activation;
pub mod clipboard;
pub mod crashdump;
pub mod dragout;
#[cfg(windows)]
pub mod filedialog;
#[cfg(target_os = "linux")]
pub mod gestures;
#[cfg(target_os = "linux")]
pub mod pointer;
#[cfg(target_os = "linux")]
pub mod screens;
pub mod stall;
#[cfg(windows)]
pub mod windows;

/// Raising the window for another instance's link (Windows: foreground rules are looser for the
/// process the user just started; `focus_window` is enough for now).
#[cfg(not(target_os = "linux"))]
pub mod activation {
    /// What [`raise`] did (see the Linux module).
    #[allow(dead_code)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Raise {
        Token,
        NoToken,
        Direct,
    }

    /// Windows: restores and raises the window (`SetForegroundWindow`; the launching process
    /// allowed it); when Windows keeps it behind, the taskbar button flashes (`NoToken`).
    #[cfg(windows)]
    pub fn raise(window: &winit::window::Window, _token: Option<&str>, _attention: bool) -> Raise {
        if super::windows::bring_to_front(window) {
            tracing::info!("the window was brought to the front");
            Raise::Direct
        } else {
            tracing::info!("Windows kept the window behind: its taskbar button flashes");
            window.request_user_attention(Some(winit::window::UserAttentionType::Critical));
            Raise::NoToken
        }
    }

    #[cfg(not(windows))]
    pub fn raise(window: &winit::window::Window, _token: Option<&str>, _attention: bool) -> Raise {
        window.set_minimized(false);
        window.focus_window();
        Raise::Direct
    }

    /// KWin exists on Linux only.
    pub fn kwin_available(_window: &winit::window::Window) -> bool {
        false
    }

    pub fn raise_via_kwin(_window: &winit::window::Window) {}
}

/// Touchpad pinch and swipe: Wayland only for now (Windows precision touchpads need the
/// `WM_POINTER`/gesture messages, macOS is native SwiftUI).
#[cfg(not(target_os = "linux"))]
pub mod gestures {
    use glam::Vec2;
    use winit::window::Window;

    #[allow(dead_code)]
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Event {
        PinchBegin { fingers: u32 },
        PinchUpdate { delta: Vec2, scale: f64, rotation: f64 },
        PinchEnd { cancelled: bool },
        SwipeBegin { fingers: u32 },
        SwipeUpdate { delta: Vec2 },
        SwipeEnd { cancelled: bool },
    }

    pub struct Gestures;

    impl Gestures {
        pub fn connect(_window: &Window) -> Option<Self> {
            None
        }

        pub fn poll(&mut self) -> Vec<Event> {
            Vec::new()
        }
    }
}

/// The pointer during a drag from another app: X11 only (winit reports positions on Windows).
#[cfg(not(target_os = "linux"))]
pub mod pointer {
    use glam::Vec2;
    use winit::window::Window;

    pub struct PointerProbe;

    impl PointerProbe {
        pub fn connect(_window: &Window) -> Option<Self> {
            None
        }

        pub fn position(&self, _window: &Window) -> Option<Vec2> {
            None
        }
    }
}

/// Screens and windows to share: X11 only for now (Windows: `EnumWindows` / DXGI duplication).
#[cfg(not(target_os = "linux"))]
pub mod screens {
    #[allow(dead_code)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum SourceKind {
        Screen,
        Window,
    }

    #[derive(Clone, Debug)]
    pub struct Thumbnail {
        pub width: u32,
        pub height: u32,
        pub rgba: Vec<u8>,
    }

    #[derive(Clone, Debug)]
    pub struct Source {
        pub id: String,
        pub kind: SourceKind,
        pub name: String,
        pub thumbnail: Option<Thumbnail>,
    }

    pub fn list(_max: usize, _thumbnail_width: u32, _own_pid: u32) -> Vec<Source> {
        Vec::new()
    }
}

/// Whether `window` is a native Wayland window (its display server paces its frames with frame
/// callbacks; on X11 nothing does).
pub fn is_wayland_window(window: &winit::window::Window) -> bool {
    use winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
    window.window_handle().is_ok_and(|h| matches!(h.as_raw(), RawWindowHandle::Wayland(_)))
}

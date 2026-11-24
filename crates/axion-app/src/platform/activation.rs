//! Raising the window when another app opened a link (`xdg-open`, `axion URL`).
//!
//! Wayland compositors only let a client take the focus with an xdg-activation token that a
//! focused client (the launcher) handed out. The launcher's token travels in its environment
//! (`XDG_ACTIVATION_TOKEN`, or `DESKTOP_STARTUP_ID`); the second `axion` process forwards it to
//! the running one (`crate::instance`), which calls `xdg_activation_v1.activate` with it on its
//! window's surface. winit 0.30 cannot activate an existing window with a given token, so this
//! joins its connection the way `dragout` does. Without a token (or a compositor that has no
//! xdg-activation) the window is only asked for attention.
//!
//! On X11 `Window::focus_window` (`_NET_ACTIVE_WINDOW`) does the raising.

use wayland_backend::client::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use winit::window::{UserAttentionType, Window};

struct State;

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<XdgActivationV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &XdgActivationV1,
        _: <XdgActivationV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// Un-minimizes `window` and brings it to the front. `token` is the launcher's activation
/// token, if there was one.
pub fn raise(window: &Window, token: Option<&str>) {
    window.set_minimized(false);
    if let Ok(display) = window.display_handle()
        && let RawDisplayHandle::Wayland(handle) = display.as_raw()
    {
        if let Some(token) = token
            && let Ok(RawWindowHandle::Wayland(w)) = window.window_handle().map(|h| h.as_raw())
            && activate_wayland(handle.display.as_ptr(), w.surface.as_ptr(), token)
        {
            return;
        }
        // No token or no xdg-activation: the compositor decides from the attention request.
        window.request_user_attention(Some(UserAttentionType::Critical));
        window.focus_window();
        return;
    }
    window.focus_window();
}

fn activate_wayland(display: *mut std::ffi::c_void, surface: *mut std::ffi::c_void, token: &str) -> bool {
    // SAFETY: `display` is the `wl_display` of the window's connection (from its raw display
    // handle); winit keeps it open while the window exists, which outlives this call.
    let backend = unsafe { Backend::from_foreign_display(display.cast()) };
    let conn = Connection::from_backend(backend);
    let Ok((globals, queue)) = registry_queue_init::<State>(&conn) else { return false };
    let qh = queue.handle();
    let Ok(activation) = globals.bind::<XdgActivationV1, _, _>(&qh, 1..=1, ()) else {
        tracing::debug!("raising the window: the compositor has no xdg-activation");
        return false;
    };
    // SAFETY: `surface` is the window's `wl_surface` (raw window handle), alive as long as the
    // window; `from_ptr` checks the object's interface.
    let Ok(id) = (unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }) else {
        return false;
    };
    let Ok(surface) = WlSurface::from_id(&conn, id) else { return false };
    activation.activate(token.to_owned(), &surface);
    activation.destroy();
    let sent = conn.flush().is_ok();
    tracing::debug!(sent, "raised the window with the launcher's activation token");
    sent
}

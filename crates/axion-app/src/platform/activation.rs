//! Raising the window when another app opened a link (`xdg-open`, `axion URL`).
//!
//! Wayland compositors only let a client take the focus with an xdg-activation token that a
//! focused client (the launcher) handed out. The launcher's token travels in its environment
//! (`XDG_ACTIVATION_TOKEN`, or `DESKTOP_STARTUP_ID`); the second `axion` process forwards it to
//! the running one (`crate::instance`), which calls `xdg_activation_v1.activate` with it on its
//! window's surface. winit 0.30 cannot activate an existing window with a given token, so this
//! joins its connection the way `dragout` does. Without a token (or a compositor that has no
//! xdg-activation) the window asks for attention: KWin then marks its taskbar entry but leaves
//! the focus where it is.
//!
//! Many launchers have no token to give: an app running under XWayland (Discord by default), a
//! terminal, a script. KDE's own chain (`xdg-open` -> `kde-open` -> KIO) does pass on the token
//! of the app that called it, so on Plasma it is the calling app that decides. For the launches
//! without one, and for tokens KWin refuses (no input serial, or the user did something else
//! since), [`raise_via_kwin`] asks KWin itself with a one-shot KWin script, as the PiP window's
//! keep-above does (`window.raise_via_kwin`).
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

/// What [`raise`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raise {
    /// Wayland: `xdg_activation_v1.activate` went out with the launcher's token (the compositor
    /// may still refuse it: the window then gets no focus event).
    Token,
    /// Wayland without a usable token: the window asked for attention (if `attention`).
    NoToken,
    /// Not Wayland: the window manager was asked directly.
    Direct,
}

/// Brings `window` to the front. `token` is the launcher's activation token, if there was one;
/// without one a Wayland window only asks for attention, and only if `attention` (a caller
/// that raises it another way next passes false).
pub fn raise(window: &Window, token: Option<&str>, attention: bool) -> Raise {
    if let Ok(display) = window.display_handle()
        && let RawDisplayHandle::Wayland(handle) = display.as_raw()
    {
        // (Un-minimizing is not a thing on Wayland: activating does it.)
        if let Some(token) = token
            && let Ok(RawWindowHandle::Wayland(w)) = window.window_handle().map(|h| h.as_raw())
            && activate_wayland(handle.display.as_ptr(), w.surface.as_ptr(), token)
        {
            tracing::info!("raising the window with the launcher's activation token");
            return Raise::Token;
        }
        tracing::info!(token = token.is_some(), attention, "raising the window: no usable activation token");
        if attention {
            // The compositor decides from the attention request.
            window.request_user_attention(Some(UserAttentionType::Critical));
        }
        return Raise::NoToken;
    }
    window.set_minimized(false);
    window.focus_window();
    Raise::Direct
}

/// Whether [`raise_via_kwin`] can work for `window`: a Wayland window on KDE Plasma.
pub fn kwin_available(window: &Window) -> bool {
    let wayland = window.display_handle().is_ok_and(|d| matches!(d.as_raw(), RawDisplayHandle::Wayland(_)));
    wayland && std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| on_kde(&d))
}

fn on_kde(current_desktop: &str) -> bool {
    current_desktop.split(':').any(|d| d.eq_ignore_ascii_case("KDE"))
}

/// Asks KWin to activate `window` (un-minimize it, switch to its desktop, give it the focus)
/// with a one-shot KWin script over D-Bus, on a helper thread. For launches whose activation
/// token was missing or refused: KWin's scripting is not bound by focus-stealing prevention.
pub fn raise_via_kwin(window: &Window) {
    let script = kwin_script(std::process::id(), &window.title());
    let spawned =
        std::thread::Builder::new().name("kwin-raise".into()).spawn(move || match run_kwin_script(&script) {
            Ok(()) => tracing::info!("KWin was asked to bring the window to the front"),
            Err(e) => tracing::warn!("could not ask KWin to bring the window to the front: {e}"),
        });
    if let Err(e) = spawned {
        tracing::warn!("could not ask KWin to bring the window to the front: {e}");
    }
}

/// The KWin script that activates the window of process `pid` whose caption starts with
/// `caption` (else the last normal window of the process). KWin 6 (`windowList`,
/// `activeWindow`) with a fallback for KWin 5 (`clientList`, `activeClient`).
fn kwin_script(pid: u32, caption: &str) -> String {
    // A JSON string is a JavaScript string literal.
    let caption = serde_json::to_string(caption).unwrap_or_else(|_| "\"\"".into());
    format!(
        r#"(function () {{
var list = workspace.windowList ? workspace.windowList() : workspace.clientList();
var caption = {caption};
var pick = null, last = null;
for (var i = 0; i < list.length; i++) {{
    var w = list[i];
    if (w.pid !== {pid} || !w.normalWindow) continue;
    last = w;
    if (caption.length > 0 && w.caption.indexOf(caption) === 0) pick = w;
}}
var w = pick || last;
if (!w) return;
if (w.minimized) w.minimized = false;
if ("activeWindow" in workspace) workspace.activeWindow = w; else workspace.activeClient = w;
}})();
"#
    )
}

fn run_kwin_script(script: &str) -> anyhow::Result<()> {
    use std::io::Write as _;
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let name = format!(
        "axion-raise-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    // KWin reads the script from a file. `create_new` never follows a link someone left there.
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, std::path::PathBuf::from);
    let path = dir.join(format!("{name}.js"));
    let _ = std::fs::remove_file(&path);
    std::fs::File::options().write(true).create_new(true).open(&path)?.write_all(script.as_bytes())?;
    let result = (|| -> anyhow::Result<()> {
        const KWIN: Option<&str> = Some("org.kde.KWin");
        const SCRIPTING: Option<&str> = Some("org.kde.kwin.Scripting");
        let connection = zbus::blocking::Connection::session()?;
        let file = path.to_string_lossy().into_owned();
        let reply =
            connection.call_method(KWIN, "/Scripting", SCRIPTING, "loadScript", &(file, name.as_str()))?;
        let id: i32 = reply.body().deserialize()?;
        if id >= 0 {
            let object = format!("/Scripting/Script{id}");
            connection.call_method(KWIN, object.as_str(), Some("org.kde.kwin.Script"), "run", &())?;
        } else {
            connection.call_method(KWIN, "/Scripting", SCRIPTING, "start", &())?;
        }
        // One-shot: it ran when it was started.
        connection.call_method(KWIN, "/Scripting", SCRIPTING, "unloadScript", &(name.as_str(),))?;
        Ok(())
    })();
    let _ = std::fs::remove_file(&path);
    result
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kde_is_found_in_the_desktop_list() {
        assert!(on_kde("KDE"));
        assert!(on_kde("kde"));
        assert!(on_kde("ubuntu:KDE"));
        assert!(!on_kde("GNOME"));
        assert!(!on_kde("KDEish"));
        assert!(!on_kde(""));
    }

    #[test]
    fn the_kwin_script_quotes_the_caption() {
        let script = kwin_script(4242, "Axion - \"quoted\" \\ title\n");
        assert!(script.contains("w.pid !== 4242"), "{script}");
        assert!(script.contains(r#"var caption = "Axion - \"quoted\" \\ title\n";"#), "{script}");
    }
}

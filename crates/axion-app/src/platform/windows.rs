//! Windows-only window helpers (Win32).

use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// The work area (the monitor without the taskbar) of the monitor the window is on, in
/// physical pixels: left, top, right, bottom.
fn work_area(window: &Window) -> Option<(i32, i32, i32, i32)> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::Win32(win32) = handle.as_raw() else { return None };
    let hwnd = win32.hwnd.get() as windows_sys::Win32::Foundation::HWND;
    // SAFETY: `hwnd` is this process's live window (winit keeps it alive while `window` is
    // borrowed); MonitorFromWindow only reads it and always returns a monitor with
    // MONITOR_DEFAULTTONEAREST.
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    if monitor.is_null() {
        return None;
    }
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `monitor` came from MonitorFromWindow above; `info` is a properly sized
    // MONITORINFO with `cbSize` set, which GetMonitorInfoW fills in.
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return None;
    }
    let r = info.rcWork;
    Some((r.left, r.top, r.right, r.bottom))
}

/// A new window at its default size and place: shrunk to fit the monitor's work area if it is
/// larger (a 1440 x 900 window at 150 % scale is wider than a 1920 x 1080 screen), and centred
/// in it. Windows' own default place ignores the taskbar and the window's size.
pub fn fit_to_work_area(window: &Window) {
    let Some((left, top, right, bottom)) = work_area(window) else { return };
    let (area_w, area_h) = ((right - left).max(1) as u32, (bottom - top).max(1) as u32);
    let (outer, inner) = (window.outer_size(), window.inner_size());
    let (frame_w, frame_h) =
        (outer.width.saturating_sub(inner.width), outer.height.saturating_sub(inner.height));
    let (width, height) = (outer.width.min(area_w), outer.height.min(area_h));
    if (width, height) != (outer.width, outer.height) {
        let _ = window.request_inner_size(PhysicalSize::new(
            width.saturating_sub(frame_w),
            height.saturating_sub(frame_h),
        ));
    }
    let x = left + (area_w.saturating_sub(width) / 2) as i32;
    let y = top + (area_h.saturating_sub(height) / 2) as i32;
    window.set_outer_position(PhysicalPosition::new(x, y));
}

// ---------------------------------------------------------------- custom frame

use std::cell::Cell;

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::Shell::{
    DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowRect, HTCLIENT, HTMAXBUTTON, TITLEBARINFOEX, WM_GETTITLEBARINFOEX, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN,
    WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE,
};
use winit::platform::windows::{CornerPreference, WindowAttributesExtWindows as _};
use winit::window::WindowAttributes;

/// `WM_MOUSELEAVE` (in the Controls part of the Win32 API, not worth a feature for one value).
const WM_MOUSELEAVE: u32 = 0x02A3;
/// `MK_LBUTTON`: the left button is down (a mouse message's `wParam`).
const MK_LBUTTON: WPARAM = 0x0001;
/// The subclass id of the frame hook (one per window).
const FRAME_HOOK_ID: usize = 0x4158_4652; // "AXFR"

/// The window attributes the custom frame needs on Windows: a DWM shadow and the 1 px system
/// border around the undecorated window, and Windows 11's rounded corners (DWM cuts them: the
/// DX12 swap chain has no alpha for Axion to round them itself). Nothing changes with the
/// system frame.
pub fn frame_attributes(attributes: WindowAttributes, custom: bool) -> WindowAttributes {
    if !custom {
        return attributes;
    }
    attributes.with_undecorated_shadow(true).with_corner_preference(CornerPreference::Round)
}

fn hwnd_of(window: &Window) -> Option<windows_sys::Win32::Foundation::HWND> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::Win32(win32) = handle.as_raw() else { return None };
    Some(win32.hwnd.get() as windows_sys::Win32::Foundation::HWND)
}

/// What the frame hook knows about the window: where Axion draws its zoom (maximize) button,
/// in client pixels (left, top, right, bottom), while it is shown.
struct FrameHook {
    zoom: Cell<Option<(i32, i32, i32, i32)>>,
    /// The last hit test answer, to log changes only.
    last_hit: Cell<LRESULT>,
}

impl FrameHook {
    fn on_zoom(&self, p: POINT) -> bool {
        self.zoom.get().is_some_and(|(l, t, r, b)| p.x >= l && p.x < r && p.y >= t && p.y < b)
    }
}

/// Installs the frame hook: Windows learns where the zoom button is (`WM_NCHITTEST` answers
/// `HTMAXBUTTON` there), which is what shows Windows 11's snap layouts when the pointer rests
/// on it. The hook hands the pointer messages Windows then sends for that spot (non-client ones)
/// on to winit as the client messages they were before, so the button still hovers, presses and
/// zooms as Axion's own control.
///
/// With the custom frame it also extends DWM's frame 1 px into the window: without any frame
/// DWM draws no shadow (winit's undecorated shadow alone gives none). Axion's opaque surface
/// covers that pixel.
pub fn install_frame_hook(window: &Window, custom: bool) {
    let Some(hwnd) = hwnd_of(window) else { return };
    if custom {
        let margins = MARGINS { cxLeftWidth: 1, cxRightWidth: 1, cyTopHeight: 1, cyBottomHeight: 1 };
        // SAFETY: `hwnd` is this thread's live window; `margins` is a valid MARGINS.
        if unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) } < 0 {
            tracing::debug!("DWM frame not extended: no window shadow");
        }
    }
    let hook = Box::into_raw(Box::new(FrameHook { zoom: Cell::new(None), last_hit: Cell::new(0) }));
    // SAFETY: `hwnd` is this thread's live window; the subclass gets a pointer it owns from
    // now on (freed in `frame_hook` at WM_NCDESTROY, or right here if installing failed).
    if unsafe { SetWindowSubclass(hwnd, Some(frame_hook), FRAME_HOOK_ID, hook as usize) } != 0 {
        tracing::debug!("window frame hook installed");
    } else {
        // SAFETY: not handed over: still ours alone.
        drop(unsafe { Box::from_raw(hook) });
        tracing::debug!("the window frame hook could not be installed");
    }
}

/// Where Axion draws its zoom button now (physical client pixels), `None` while it is hidden
/// (system frame, fullscreen).
pub fn set_zoom_button(window: &Window, rect: Option<(i32, i32, i32, i32)>) {
    let Some(hwnd) = hwnd_of(window) else { return };
    let mut data = 0usize;
    // SAFETY: reads back the pointer `install_frame_hook` handed to this window's subclass;
    // it lives until WM_NCDESTROY, and this runs on the window's thread before that.
    if unsafe { GetWindowSubclass(hwnd, Some(frame_hook), FRAME_HOOK_ID, &mut data) } != 0 && data != 0 {
        // SAFETY: see above; the hook is only used on this thread.
        let hook = unsafe { &*(data as *const FrameHook) };
        if hook.zoom.replace(rect) != rect {
            tracing::debug!(?rect, "zoom button for the snap layouts");
        }
    }
}

/// The point of a non-client mouse message (screen coordinates in `lParam`) in client pixels.
fn client_point(hwnd: windows_sys::Win32::Foundation::HWND, lparam: LPARAM) -> POINT {
    let mut p = POINT { x: i32::from(lparam as u16 as i16), y: i32::from((lparam >> 16) as u16 as i16) };
    // SAFETY: `hwnd` is the live window the message is for; `p` is a valid POINT.
    unsafe { ScreenToClient(hwnd, &mut p) };
    p
}

fn client_lparam(p: POINT) -> LPARAM {
    ((p.x as u16 as u32) | ((p.y as u16 as u32) << 16)) as i32 as LPARAM
}

unsafe extern "system" fn frame_hook(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: `data` is the FrameHook `install_frame_hook` leaked for this window; it is freed
    // only below, at WM_NCDESTROY, after which no message reaches this subclass.
    let hook = unsafe { &*(data as *const FrameHook) };
    // SAFETY (all DefSubclassProc calls): passes a message for this live window on to winit.
    match msg {
        WM_NCHITTEST => {
            let mut hit = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            if hit == HTCLIENT as LRESULT && hook.on_zoom(client_point(hwnd, lparam)) {
                hit = HTMAXBUTTON as LRESULT;
            }
            if hook.last_hit.replace(hit) != hit {
                tracing::debug!(hit, "window frame hit test");
            }
            hit
        }
        WM_NCMOUSEMOVE | WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK | WM_NCLBUTTONUP
            if wparam == HTMAXBUTTON as WPARAM =>
        {
            let p = client_point(hwnd, lparam);
            let (client, buttons) = match msg {
                WM_NCMOUSEMOVE => {
                    // Windows reports leaving the button (WM_NCMOUSELEAVE) only when asked.
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE | TME_NONCLIENT,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    // SAFETY: a properly sized TRACKMOUSEEVENT for this window.
                    unsafe { TrackMouseEvent(&mut track) };
                    (WM_MOUSEMOVE, 0)
                }
                WM_NCLBUTTONUP => (WM_LBUTTONUP, 0),
                _ => (WM_LBUTTONDOWN, MK_LBUTTON),
            };
            unsafe { DefSubclassProc(hwnd, client, buttons, client_lparam(p)) };
            // Windows' own hover handling is what shows the snap layouts; its handling of a
            // press there would run its modal caption-button loop instead of Axion's button.
            if msg == WM_NCMOUSEMOVE { unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) } } else { 0 }
        }
        // The shell asks where the maximize button is before it shows the snap layouts there;
        // Windows itself knows of none (the custom frame has no caption).
        WM_GETTITLEBARINFOEX if lparam != 0 => {
            let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            if let Some((l, t, r, b)) = hook.zoom.get() {
                let (mut tl, mut br) = (POINT { x: l, y: t }, POINT { x: r, y: b });
                // SAFETY: `lparam` points to the caller's TITLEBARINFOEX (the message's
                // contract); the points are valid. Index 3 is the maximize button.
                unsafe {
                    ClientToScreen(hwnd, &mut tl);
                    ClientToScreen(hwnd, &mut br);
                    let info = &mut *(lparam as *mut TITLEBARINFOEX);
                    info.rgrect[3] = RECT { left: tl.x, top: tl.y, right: br.x, bottom: br.y };
                    info.rgstate[3] = 0;
                    // The title bar: the window's top strip down to the buttons' bottom.
                    let mut window = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                    if GetWindowRect(hwnd, &mut window) != 0 {
                        info.rcTitleBar =
                            RECT { left: window.left, top: window.top, right: window.right, bottom: br.y };
                        info.rgstate[0] = 0;
                    }
                }
            }
            result
        }
        WM_NCMOUSELEAVE => {
            unsafe { DefSubclassProc(hwnd, WM_MOUSELEAVE, 0, 0) };
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }
        // winit asks for WM_MOUSELEAVE on every move; on the zoom button (non-client now) that
        // would end the hover at once.
        WM_MOUSELEAVE
            if {
                let mut p = POINT { x: 0, y: 0 };
                // SAFETY: valid out pointer; ScreenToClient as in `client_point`.
                unsafe { GetCursorPos(&mut p) != 0 && ScreenToClient(hwnd, &mut p) != 0 && hook.on_zoom(p) }
            } =>
        {
            0
        }
        WM_NCDESTROY => {
            // SAFETY: removes this subclass from its window; `data` is not used after this.
            unsafe { RemoveWindowSubclass(hwnd, Some(frame_hook), FRAME_HOOK_ID) };
            // SAFETY: the pointer came from Box::into_raw in `install_frame_hook`, and nothing
            // refers to it any more.
            drop(unsafe { Box::from_raw(data as *mut FrameHook) });
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }
        _ => unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) },
    }
}

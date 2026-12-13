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

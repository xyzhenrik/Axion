//! Which Chromium process shows which tab, for the task manager.
//!
//! Chromium keeps the renderer's process id to itself (CEF has no call for it, and the
//! sandbox puts every renderer in a process id namespace of its own, so a renderer cannot tell
//! its real id either). Instead the renderer marks itself: whenever a main frame's script
//! context is created it renames its main thread to `axt-<browser id>`, which the browser
//! reads from `/proc/<pid>/comm` (see [`marker`]). Renderers that two tabs share carry the
//! name of the one that loaded last.

use cef::*;

/// The thread name prefix of a renderer showing a browser's page.
const PREFIX: &str = "axt-";

/// The name a renderer of `browser_id` gives its main thread (Linux limits it to 15 bytes).
pub fn marker(browser_id: i32) -> String {
    format!("{PREFIX}{browser_id}")
}

/// The browser id a `/proc/<pid>/comm` text names, if it is a marker.
pub fn browser_of_marker(comm: &str) -> Option<i32> {
    comm.trim().strip_prefix(PREFIX)?.parse().ok()
}

/// Names the calling thread (`PR_SET_NAME`; the sandbox allows it). Only Linux can read the
/// name back from outside (`/proc/<pid>/comm`), so other systems keep no marker.
#[cfg(target_os = "linux")]
fn set_thread_name(name: &str) {
    let Ok(name) = std::ffi::CString::new(name) else { return };
    // SAFETY: `name` is a NUL-terminated string that outlives the call; PR_SET_NAME reads at
    // most 16 bytes of it (longer names are cut) and changes nothing else.
    unsafe {
        libc::prctl(libc::PR_SET_NAME, name.as_ptr() as libc::c_ulong, 0, 0, 0);
    }
}

#[cfg(not(target_os = "linux"))]
fn set_thread_name(_name: &str) {}

// Runs in the renderer processes.
wrap_render_process_handler! {
    pub(super) struct RendererHandlerBuilder {}

    impl RenderProcessHandler {
        fn on_context_created(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _context: Option<&mut V8Context>,
        ) {
            let (Some(browser), Some(frame)) = (browser, frame) else { return };
            if frame.is_main() == 1 {
                set_thread_name(&marker(browser.identifier()));
            }
        }
    }
}

/// Ends the process `pid` at once (`SIGKILL`): what the task manager's "End process" does to a
/// tab's renderer. The caller has checked that it is one of the browser's renderers; this
/// only refuses the browser itself and the special ids.
pub fn terminate_process(pid: u32) -> bool {
    if pid <= 1 || pid == std::process::id() {
        return false;
    }
    terminate_pid(pid)
}

#[cfg(windows)]
fn terminate_pid(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    // SAFETY: plain handle calls; the handle is checked for null and closed once.
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if handle.is_null() {
            return false;
        }
        let ended = TerminateProcess(handle, 1) != 0;
        CloseHandle(handle);
        ended
    }
}

#[cfg(unix)]
fn terminate_pid(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else { return false };
    // SAFETY: `kill` takes plain integers and has no memory effects; `pid` is neither the
    // caller (checked above) nor a process group or "every process" value (positive, above 1).
    unsafe { libc::kill(pid, libc::SIGKILL) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_round_trip_and_fit_a_thread_name() {
        assert_eq!(marker(7), "axt-7");
        assert_eq!(browser_of_marker("axt-7\n"), Some(7));
        assert_eq!(browser_of_marker("axion\n"), None);
        assert_eq!(browser_of_marker("axt-"), None);
        // 15 characters is the Linux limit: ten digits still fit.
        assert!(marker(i32::MAX).len() <= 15);
    }

    #[test]
    fn special_ids_are_never_ended() {
        assert!(!terminate_process(0));
        assert!(!terminate_process(1));
        assert!(!terminate_process(std::process::id()));
    }
}

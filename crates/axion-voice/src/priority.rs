//! Lowers the priority of the calling thread so speech recognition never competes with the page
//! or the UI. Threads that whisper.cpp starts from this thread inherit it on Linux.
//!
//! This is the one `unsafe` of the crate (two OS calls, each commented).

/// Makes the calling thread run at below-normal priority. Failure is ignored: recognition is
/// just a little less polite then.
pub fn lower_current_thread() {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: `gettid` takes no arguments and returns the calling thread's id;
        // `setpriority(PRIO_PROCESS, tid, ..)` with a thread id only changes that thread's
        // nice value (Linux treats it per-thread) and has no memory effects.
        unsafe {
            let tid = libc::syscall(libc::SYS_gettid) as libc::id_t;
            libc::setpriority(libc::PRIO_PROCESS, tid, 15);
        }
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        // SAFETY: `GetCurrentThread` returns a pseudo handle that is always valid for the
        // calling thread; `SetThreadPriority` only changes its scheduling priority.
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
    }
}

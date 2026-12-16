//! Native crashes of the browser process (Windows): a minidump in the log folder.
//!
//! A panic is a Rust error and has its own report (`crash_report`, the log file). A native
//! crash (an access violation in a graphics driver or in CEF, a stack overflow) ends the
//! process with nothing written. Windows can tell us, though: an unhandled-exception filter
//! writes `crash-<unix time>.dmp` (a minidump of the normal, small kind: thread stacks and
//! module list, no heap) next to the log, notes it in `axion.log`, and lets the system carry on
//! (the process ends as it would have). `logging.minidumps` switches it off, `logging.keep_files`
//! bounds how many stay. Nothing is uploaded, ever.
//!
//! Chromium's own crash reporter (Crashpad) is not in play: CEF enables it only when a
//! `crash_reporter.cfg` sits next to the executable, and Axion ships none. A crash of a helper
//! process (renderer, GPU process) therefore leaves no dump; it shows in `chromium.log`.
//!
//! Elsewhere this module only holds the settings (the Linux kernel writes core files itself).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(true);
static KEEP: AtomicUsize = AtomicUsize::new(5);

/// `[logging]` was read: whether dumps are written, and how many stay.
pub fn configure(enabled: bool, keep: usize) {
    ENABLED.store(enabled, Ordering::Relaxed);
    KEEP.store(keep.max(1), Ordering::Relaxed);
}

/// Installs the exception filter (Windows; nothing elsewhere). `dir` is the log folder.
pub fn install(dir: &std::path::Path) {
    #[cfg(windows)]
    imp::install(dir);
    #[cfg(not(windows))]
    let _ = dir;
}

#[cfg(windows)]
mod imp {
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;
    use std::sync::atomic::Ordering;

    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CREATE_ALWAYS, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ,
    };
    use windows_sys::Win32::System::Diagnostics::Debug::{
        EXCEPTION_POINTERS, MINIDUMP_EXCEPTION_INFORMATION, MiniDumpNormal, MiniDumpWriteDump,
        SetUnhandledExceptionFilter,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId};

    static DIR: OnceLock<PathBuf> = OnceLock::new();
    /// `EXCEPTION_CONTINUE_SEARCH`: the system handles the crash as it would have.
    const CONTINUE_SEARCH: i32 = 0;

    pub fn install(dir: &Path) {
        if DIR.set(dir.to_owned()).is_err() {
            return;
        }
        // SAFETY: registers a function with the C signature the API expects; it stays valid for
        // the life of the process.
        unsafe {
            SetUnhandledExceptionFilter(Some(filter));
        }
    }

    unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
        if !super::ENABLED.load(Ordering::Relaxed) {
            return CONTINUE_SEARCH;
        }
        let Some(dir) = DIR.get() else { return CONTINUE_SEARCH };
        let now =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let path = dir.join(format!("crash-{now}.dmp"));
        let (code, address) = if info.is_null() {
            (0, std::ptr::null_mut())
        } else {
            // SAFETY: the system passes a valid EXCEPTION_POINTERS whose record is readable.
            unsafe {
                let record = (*info).ExceptionRecord;
                if record.is_null() {
                    (0, std::ptr::null_mut())
                } else {
                    ((*record).ExceptionCode, (*record).ExceptionAddress)
                }
            }
        };
        let written = write_dump(&path, info);
        crate::logging::write_raw(&format!(
            "NATIVE CRASH: exception 0x{code:08X} at {address:p} (last startup step: {}); minidump: {}\n",
            crate::logging::last_stage(),
            if written { path.display().to_string() } else { "could not be written".to_owned() },
        ));
        if written {
            crate::logging::prune_files(dir, "crash-", ".dmp", super::KEEP.load(Ordering::Relaxed));
        }
        CONTINUE_SEARCH
    }

    fn write_dump(path: &Path, info: *const EXCEPTION_POINTERS) -> bool {
        let wide: Vec<u16> = {
            use std::os::windows::ffi::OsStrExt as _;
            path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
        };
        // SAFETY: `wide` is a NUL-terminated path; the handle is checked and closed; the
        // exception information points at the live EXCEPTION_POINTERS of the crashing thread
        // (`ClientPointers` is 0: it is in this process); dbghelp loads on first use (it is
        // in the delay-load list of axion.dll).
        unsafe {
            let file = CreateFileW(
                wide.as_ptr(),
                GENERIC_WRITE,
                FILE_SHARE_READ,
                std::ptr::null(),
                CREATE_ALWAYS,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            );
            if file == INVALID_HANDLE_VALUE {
                return false;
            }
            let exception = MINIDUMP_EXCEPTION_INFORMATION {
                ThreadId: GetCurrentThreadId(),
                ExceptionPointers: info.cast_mut(),
                ClientPointers: 0,
            };
            let ok = MiniDumpWriteDump(
                GetCurrentProcess(),
                GetCurrentProcessId(),
                file,
                MiniDumpNormal,
                if info.is_null() { std::ptr::null() } else { &exception },
                std::ptr::null(),
                std::ptr::null(),
            ) != 0;
            CloseHandle(file);
            ok
        }
    }
}

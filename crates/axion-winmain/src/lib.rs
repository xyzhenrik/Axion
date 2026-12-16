//! `axion.dll`: the browser as the client DLL of CEF's sandbox bootstrap (Windows only).
//!
//! CEF 156 ships no `cef_sandbox.lib` for Windows: the Chromium sandbox has to be set up by the
//! executable before anything else loads, and CEF's prebuilt `bootstrap.exe` is that executable.
//! The package renames it to `axion.exe` (with Axion's icon, version and manifest, see
//! `axion-winpack`); started, it loads `axion.dll` from its own folder and calls the exported
//! [`RunWinMain`] with the sandbox information, in the browser process and in every helper
//! process Chromium starts (they are `axion.exe` again, told the module with `--module`).
//!
//! The DLL is linked with CEF's delay-load list (see `build.rs`): a sandboxed renderer runs with
//! win32k system calls disabled, so `user32.dll`, `gdi32.dll` and the graphics DLLs Axion's
//! browser code imports must not load with it, only when the browser process first calls them.
//!
//! Elsewhere this library is empty; the plain `axion` binary of `axion-app` runs the browser.

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    /// The client DLL's entry point for a `/SUBSYSTEM:WINDOWS` bootstrap (`cef_sandbox_win.h`):
    /// `int RunWinMain(HINSTANCE, LPWSTR, int, void* sandbox_info, cef_version_info_t*)`. The
    /// command line is read again by the browser (`GetCommandLineW`), so only the sandbox
    /// information is used. Returns the process's exit code.
    // SAFETY: `RunWinMain` is the name the bootstrap looks up with `GetProcAddress`; no other
    // symbol of the process has it.
    #[unsafe(no_mangle)]
    #[allow(non_snake_case)] // the name is CEF's
    pub extern "C" fn RunWinMain(
        _instance: *mut c_void,
        _command_line: *const u16,
        _show: i32,
        sandbox_info: *mut c_void,
        _version_info: *mut c_void,
    ) -> i32 {
        axion_engine::cef::set_sandbox_info(sandbox_info);
        // A panic must not unwind into the bootstrap (C code): it ends here, with the exit
        // code Rust's `main` would give. The browser's `Drop` (saving the session) has run by
        // then, and the panic hook has written its report.
        match std::panic::catch_unwind(axion_app::run) {
            Ok(Ok(())) => 0,
            // `run` has logged the error (log file, see `axion_app::logging`) and shown the
            // "Axion could not start" dialog already; the log line is the one more place a
            // reader of `axion.log` looks.
            Ok(Err(e)) => {
                tracing::error!("RunWinMain: the browser ended with an error: {e:#}");
                1
            }
            // The panic hook wrote the log, the crash report and the dialog (before the first
            // frame).
            Err(_) => {
                tracing::error!("RunWinMain: the browser panicked (see the report above)");
                101
            }
        }
    }
}

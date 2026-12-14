//! `axion`: the browser program (everything is in the library, see `axion_app::run`).

// Windows: a GUI program, so starting Axion opens no console window (Chromium's helper
// processes are the same executable). Logs still reach a redirected stderr (`axion > log 2>&1`).
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() -> anyhow::Result<()> {
    axion_app::run()
}

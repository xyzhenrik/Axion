//! `cargo run -p axion-ffi --bin gen-settings-bundle -- DIR`: writes the iOS/iPadOS app's
//! `Settings.bundle` (the browser settings shown in the system Settings app) into `DIR`, e.g.
//! `apple/AxionIOS/Settings.bundle`. Generated from the settings schema, never committed.

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args_os().nth(1).map(PathBuf::from).ok_or("usage: gen-settings-bundle DIR")?;
    // A stale file of a pane that no longer exists must not stay behind.
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    axion_ffi::settings_bundle::write_bundle(&dir)?;
    Ok(())
}

//! The Reader script's pure helpers (CSS variable mapping, reading time, direction, progress),
//! run by Node (`pure.js`). Skipped where Node is not installed.

use std::path::Path;
use std::process::Command;

#[test]
fn the_script_helpers_behave() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let output =
        Command::new("node").arg(root.join("tests/pure.js")).arg(root.join("src/reader.js")).output();
    let Ok(output) = output else {
        eprintln!("node is not installed: the Reader script test is skipped");
        return;
    };
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

//! `ctrlwheel.js`, run by Node against a stand-in window (`ctrlwheel_test.js`). Skipped where
//! Node is not installed.

use std::path::Path;
use std::process::Command;

#[test]
fn the_ctrl_wheel_script_reports_what_the_page_used() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let output = Command::new("node")
        .arg(root.join("tests/ctrlwheel_test.js"))
        .arg(root.join("src/ctrlwheel.js"))
        .output();
    let Ok(output) = output else {
        eprintln!("node is not installed: the ctrl wheel script test is skipped");
        return;
    };
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

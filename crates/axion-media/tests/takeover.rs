//! The bridge's takeover (Axion's player covering a fullscreen video), run by Node against
//! stand-in DOM elements (`takeover_follow.js`): after a pre-roll the cover follows the content
//! element. Skipped where Node is not installed.

use std::path::Path;
use std::process::Command;

#[test]
fn the_takeover_follows_the_content_after_a_pre_roll() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let output = Command::new("node")
        .arg(root.join("tests/takeover_follow.js"))
        .arg(root.join("src/bridge.js"))
        .output();
    let Ok(output) = output else {
        eprintln!("node is not installed: the takeover test is skipped");
        return;
    };
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

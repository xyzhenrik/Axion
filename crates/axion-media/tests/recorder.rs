//! The bridge's MediaSource recorder, run by Node against stand-in `MediaSource` /
//! `SourceBuffer` classes (`recorder_hook.js`). Skipped where Node is not installed.

use std::path::Path;
use std::process::Command;

#[test]
fn the_recorder_hook_sends_what_the_page_appends() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let output = Command::new("node")
        .arg(root.join("tests/recorder_hook.js"))
        .arg(root.join("src/bridge.js"))
        .output();
    let Ok(output) = output else {
        eprintln!("node is not installed: the recorder hook test is skipped");
        return;
    };
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

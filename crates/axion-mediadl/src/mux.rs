//! Joining tracks into one playable file with `ffmpeg` (stream copy, nothing re-encoded).
//! Without `ffmpeg` the downloader falls back (see the crate docs): a `.ts` concatenation for
//! MPEG-TS, init + segments for fragmented MP4, and for a separate audio track the video
//! alone, which the item's status line says.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Which `ffmpeg` to use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Ffmpeg {
    /// The first `ffmpeg` on `PATH`, when there is one.
    #[default]
    Auto,
    /// This program.
    Path(PathBuf),
    /// Never (the fallbacks).
    Off,
}

impl Ffmpeg {
    /// The program to run, if any.
    pub fn program(&self) -> Option<PathBuf> {
        match self {
            Self::Off => None,
            Self::Path(p) => Some(p.clone()),
            Self::Auto => find_on_path("ffmpeg"),
        }
    }
}

/// An executable called `name` in one of the `PATH` folders.
pub fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join(name)).find(|p| p.is_file())
}

/// Copies the streams of `inputs` into `out`: the first input's video (else everything of it)
/// and, with two inputs, the second one's audio. Fails with ffmpeg's last message.
pub fn run(ffmpeg: &Path, inputs: &[&Path], out: &Path, cancel: &Arc<AtomicBool>) -> Result<(), String> {
    let mut command = Command::new(ffmpeg);
    command.args(["-nostdin", "-y", "-v", "error"]);
    for input in inputs {
        command.arg("-i").arg(input);
    }
    if inputs.len() == 2 {
        command.args(["-map", "0:v:0", "-map", "1:a:0"]);
    } else {
        // Data and subtitle streams of a TS don't fit an MP4.
        command.args(["-map", "0:v?", "-map", "0:a?"]);
    }
    command.args(["-c", "copy"]);
    if out.extension().is_some_and(|e| e == "mp4" || e == "m4a") {
        command.args(["-movflags", "+faststart"]);
    }
    command.arg(out);
    command.stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    // Reading stderr after the exit is fine: with `-v error` it stays far below a pipe buffer.
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut message = String::new();
                if let Some(mut stderr) = child.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut stderr, &mut message);
                }
                return if status.success() {
                    Ok(())
                } else {
                    Err(message.lines().last().unwrap_or("ffmpeg failed").trim().to_owned())
                };
            }
            Ok(None) if cancel.load(Ordering::Relaxed) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("cancelled".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(30)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

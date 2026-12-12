//! Finishing a recording: the buffers a page appended to its `MediaSource` (the browser
//! writes one file per `SourceBuffer`: its initialisation segment, then the media segments in
//! the order they were appended) become one playable file, joined like the tracks of a stream
//! download.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use axion_i18n::tr;

use crate::error::Failure;
use crate::mux::Ffmpeg;
use crate::{NOTE_MUX_FAILED, NOTE_NO_AUDIO, Output, mux, sanitize, unique_path};

/// One recorded `SourceBuffer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedTrack {
    pub path: PathBuf,
    /// What the page said the buffer holds (`audio/mp4; codecs="mp4a.40.2"`).
    pub mime: String,
}

impl RecordedTrack {
    fn audio(&self) -> bool {
        self.mime.trim_start().to_ascii_lowercase().starts_with("audio/")
    }

    fn webm(&self) -> bool {
        self.mime.to_ascii_lowercase().contains("webm")
    }
}

/// Joins the recorded tracks into `directory/name.ext`. `scratch` is where the joined file is
/// made first. The recorded files are left to the caller to remove.
pub fn finish(
    tracks: &[RecordedTrack],
    directory: &Path,
    name: &str,
    scratch: &Path,
    ffmpeg: &Ffmpeg,
    cancel: &Arc<AtomicBool>,
) -> Result<Output, Failure> {
    let tracks: Vec<&RecordedTrack> =
        tracks.iter().filter(|t| std::fs::metadata(&t.path).is_ok_and(|m| m.len() > 0)).collect();
    let video = tracks.iter().find(|t| !t.audio()).copied();
    let audio = tracks.iter().find(|t| t.audio()).copied();
    let main = video.or(audio).ok_or_else(|| Failure::Invalid("nothing was recorded".into()))?;
    let both = video.is_some() && audio.is_some();
    let name = sanitize(name);
    std::fs::create_dir_all(directory).map_err(Failure::from)?;
    let single_ext = match (main.webm(), main.audio()) {
        (true, _) => "webm",
        (false, true) => "m4a",
        (false, false) => "mp4",
    };
    let mut note = String::new();
    let mut joined = None;
    if both {
        let ext = if video.is_some_and(RecordedTrack::webm) && audio.is_some_and(RecordedTrack::webm) {
            "webm"
        } else {
            "mp4"
        };
        match ffmpeg.program() {
            Some(program) => {
                let out = scratch.join(format!("joined.{ext}"));
                // The video first, then the audio.
                let inputs: Vec<&Path> = [Some(main.path.as_path()), audio.map(|a| a.path.as_path())]
                    .into_iter()
                    .flatten()
                    .collect();
                match mux::run(&program, &inputs, &out, cancel) {
                    Ok(()) => joined = Some((out, ext)),
                    Err(why) => {
                        tracing::warn!("ffmpeg failed on a recording: {why}");
                        note = tr(NOTE_MUX_FAILED).to_owned();
                    }
                }
            }
            None => note = tr(NOTE_NO_AUDIO).to_owned(),
        }
    }
    let (source, ext) = joined.unwrap_or_else(|| (main.path.clone(), single_ext));
    let path = unique_path(directory, &name, ext);
    std::fs::copy(&source, &path).map_err(Failure::from)?;
    let size = std::fs::metadata(&path).map_or(0, |m| m.len());
    Ok(Output { path, size, note })
}

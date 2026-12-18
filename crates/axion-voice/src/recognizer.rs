//! Speech to text with whisper.cpp (feature `whisper`).

use std::path::Path;

use crate::Error;

/// Whether this build can recognise speech at all.
pub fn recognizer_available() -> bool {
    cfg!(feature = "whisper")
}

/// Whisper wants at least a second of audio; shorter input is padded with silence.
const MIN_SAMPLES: usize = 16_000 + 1600;

#[cfg(feature = "whisper")]
pub struct Recognizer {
    // The context must outlive the state; both are dropped together.
    _context: whisper_rs::WhisperContext,
    state: whisper_rs::WhisperState,
    threads: i32,
    /// `auto` or an ISO 639-1 code.
    language: String,
}

#[cfg(feature = "whisper")]
impl Recognizer {
    /// Loads the model at `path`. `language` is `None` to let the model detect it.
    pub fn load(path: &Path, threads: u32, language: Option<&str>) -> Result<Self, Error> {
        if !path.exists() {
            return Err(Error::ModelMissing(path.to_path_buf()));
        }
        // whisper.cpp and ggml print to stderr by default; with no log backend this silences them.
        whisper_rs::install_logging_hooks();
        let mut params = whisper_rs::WhisperContextParameters::default();
        // The CPU is enough for these models and keeps the GPU free for the page.
        params.use_gpu(false);
        let context = whisper_rs::WhisperContext::new_with_params(path, params)
            .map_err(|e| Error::ModelLoad(e.to_string()))?;
        let state = context.create_state().map_err(|e| Error::ModelLoad(e.to_string()))?;
        Ok(Self {
            _context: context,
            state,
            threads: i32::try_from(threads.clamp(1, 16)).unwrap_or(2),
            language: language.unwrap_or("auto").to_owned(),
        })
    }

    /// Transcribes 16 kHz mono `audio`. `partial` trades accuracy for speed (a shorter audio
    /// context), used for the text shown while the user still talks.
    pub fn transcribe(&mut self, audio: &[f32], partial: bool) -> Result<String, Error> {
        use whisper_rs::{FullParams, SamplingStrategy};
        let mut padded;
        let audio = if audio.len() < MIN_SAMPLES {
            padded = audio.to_vec();
            padded.resize(MIN_SAMPLES, 0.0);
            &padded[..]
        } else {
            audio
        };
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_n_threads(self.threads);
        params.set_language(Some(&self.language));
        params.set_translate(false);
        params.set_no_context(true);
        params.set_single_segment(partial);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        params.set_suppress_blank(true);
        params.set_suppress_nst(true);
        params.set_temperature(0.0);
        if partial {
            // 50 audio-context steps per second; a little more than the audio itself.
            let steps = (audio.len() as f32 / 16_000.0 * 50.0) as i32 + 150;
            params.set_audio_ctx(steps.clamp(300, 1500));
        }
        self.state.full(params, audio).map_err(|e| Error::Recognition(e.to_string()))?;
        let mut segments = Vec::new();
        for segment in self.state.as_iter() {
            // Whisper's own "no speech" guess for the segment: drop what it says is noise.
            if segment.no_speech_probability() > 0.8 {
                continue;
            }
            segments
                .push(segment.to_str_lossy().map_err(|e| Error::Recognition(e.to_string()))?.into_owned());
        }
        Ok(crate::transcript::assemble(segments.iter().map(String::as_str)))
    }
}

#[cfg(not(feature = "whisper"))]
pub struct Recognizer;

#[cfg(not(feature = "whisper"))]
impl Recognizer {
    pub fn load(_path: &Path, _threads: u32, _language: Option<&str>) -> Result<Self, Error> {
        Err(Error::NoRecognizer)
    }

    pub fn transcribe(&mut self, _audio: &[f32], _partial: bool) -> Result<String, Error> {
        Err(Error::NoRecognizer)
    }
}

#[cfg(all(test, feature = "whisper"))]
mod tests {
    use super::*;

    #[test]
    fn a_missing_model_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let err = Recognizer::load(&dir.path().join("nope.bin"), 1, None).err().unwrap();
        assert!(matches!(err, Error::ModelMissing(_)));
    }

    #[test]
    fn a_file_that_is_not_a_model_is_refused_by_whisper_cpp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("junk.bin");
        std::fs::write(&path, vec![7u8; 4096]).unwrap();
        let err = Recognizer::load(&path, 1, None).err().unwrap();
        assert!(matches!(err, Error::ModelLoad(_)), "{err}");
    }
}

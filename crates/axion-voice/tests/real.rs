//! Tests that need real hardware or a downloaded model. Run with
//! `cargo test -p axion-voice --release -- --ignored --nocapture`.
//!
//! * `AXION_VOICE_TEST_MODEL`: path of a `ggml-*.bin` Whisper model.
//! * `AXION_VOICE_TEST_WAV`: a 16 kHz mono 16-bit WAV with speech.
//! * `AXION_VOICE_TEST_EXPECT`: a word the transcript must contain (lowercase).

use axion_voice::Recognizer;
use axion_voice::capture::Capture;
use axion_voice::vad::level_db;

/// Reads a 16 kHz mono 16-bit PCM WAV (a plain 44-byte header or a `data` chunk further in).
fn read_wav(path: &str) -> Vec<f32> {
    let bytes = std::fs::read(path).expect("wav file");
    let at = bytes.windows(4).position(|w| w == b"data").expect("data chunk") + 8;
    bytes[at..].chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0).collect()
}

#[test]
#[ignore = "needs a Whisper model and a WAV file"]
fn transcribes_a_wav() {
    let (Ok(model), Ok(wav)) =
        (std::env::var("AXION_VOICE_TEST_MODEL"), std::env::var("AXION_VOICE_TEST_WAV"))
    else {
        eprintln!("AXION_VOICE_TEST_MODEL and AXION_VOICE_TEST_WAV not set: skipped");
        return;
    };
    let audio = read_wav(&wav);
    let started = std::time::Instant::now();
    let mut recognizer = Recognizer::load(std::path::Path::new(&model), 2, None).expect("model loads");
    eprintln!("model loaded in {:?}", started.elapsed());
    let started = std::time::Instant::now();
    let text = recognizer.transcribe(&audio, false).expect("transcribes");
    eprintln!("{:.1} s of audio in {:?}: {text:?}", audio.len() as f32 / 16_000.0, started.elapsed());
    let partial = recognizer.transcribe(&audio[..audio.len().min(16_000 * 4)], true).expect("partial");
    eprintln!("partial: {partial:?}");
    assert!(!text.is_empty());
    if let Ok(expect) = std::env::var("AXION_VOICE_TEST_EXPECT") {
        assert!(text.to_lowercase().contains(&expect), "{text:?} lacks {expect:?}");
    }
}

#[test]
#[ignore = "opens the real microphone for half a second"]
fn the_microphone_delivers_audio() {
    let mut capture = match Capture::open() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("no capture here: {e}");
            return;
        }
    };
    let mut pcm = Vec::new();
    for _ in 0..25 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        capture.drain(&mut pcm).expect("stream ok");
    }
    eprintln!("{} samples (16 kHz mono) in 0.5 s, level {:.1} dBFS", pcm.len(), level_db(&pcm));
    assert!(pcm.len() > 4000);
}

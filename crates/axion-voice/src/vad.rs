//! A small energy-based speech detector: when did the user start talking, and when did they stop.
//!
//! It works on 20 ms frames of 16 kHz mono audio. A frame is "voiced" when its level is
//! `margin_db` above the background noise (tracked while nobody talks) and above an absolute
//! floor. Speech starts after `min_speech_ms` of voiced frames in a row (so a click does not
//! count) and ends after `silence_seconds` without a voiced frame; if nothing is said for
//! `start_timeout_seconds` the listener gives up. This is the same behaviour as the Apple apps'
//! `address.voice_silence_seconds` / `address.voice_start_timeout_seconds`.

use crate::resample::TARGET_RATE;

/// Frame length the detector works on (milliseconds).
pub const FRAME_MS: u32 = 20;
/// Frames at the start that only measure the background noise (200 ms).
const CALIBRATION_FRAMES: u32 = 10;
/// Levels within this range (dB) over the calibration count as a steady background.
const STEADY_RANGE_DB: f32 = 10.0;
/// Samples in one frame.
pub const FRAME_LEN: usize = (TARGET_RATE * FRAME_MS / 1000) as usize;

/// Detector settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VadConfig {
    /// How far above the background noise speech must be (dB).
    pub margin_db: f32,
    /// Sounds quieter than this are never speech (dBFS).
    pub min_level_db: f32,
    /// Voiced audio this long (ms) starts speech.
    pub min_speech_ms: u32,
    /// Speech ends after this much silence (seconds).
    pub silence_seconds: f32,
    /// Give up after this long without speech (seconds).
    pub start_timeout_seconds: f32,
}

impl Default for VadConfig {
    fn default() -> Self {
        Self {
            margin_db: 9.0,
            min_level_db: -50.0,
            min_speech_ms: 120,
            silence_seconds: 1.5,
            start_timeout_seconds: 6.0,
        }
    }
}

/// What a frame changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VadEvent {
    /// Nothing new.
    None,
    /// The user started talking.
    SpeechStarted,
    /// The user stopped talking (silence for `silence_seconds`).
    SpeechEnded,
    /// Nobody said anything for `start_timeout_seconds`.
    TimedOut,
}

/// The detector.
#[derive(Debug)]
pub struct Vad {
    config: VadConfig,
    /// The background level (dBFS); `None` until the first frame.
    noise_db: Option<f32>,
    voiced_run: u32,
    silent_run: u32,
    frames: u32,
    in_speech: bool,
    finished: bool,
    /// Frame number (1-based) of the last voiced frame, and of the one speech started at.
    last_voiced: Option<u32>,
    speech_start: Option<u32>,
    /// The loudest frame of the calibration.
    calibration_max: f32,
}

/// The level of a frame in dBFS (full scale = 0).
pub fn level_db(frame: &[f32]) -> f32 {
    if frame.is_empty() {
        return -120.0;
    }
    let mean_square = frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32;
    10.0 * (mean_square + 1e-12).log10()
}

impl Vad {
    /// A detector with `config`.
    pub fn new(config: VadConfig) -> Self {
        Self {
            config,
            noise_db: None,
            voiced_run: 0,
            silent_run: 0,
            frames: 0,
            in_speech: false,
            finished: false,
            last_voiced: None,
            speech_start: None,
            calibration_max: -120.0,
        }
    }

    /// Whether speech has started (and not ended).
    pub fn in_speech(&self) -> bool {
        self.in_speech
    }

    /// The 0-based index of the first frame of the speech that started, and the 0-based index
    /// just past the last voiced frame.
    pub fn speech_span(&self) -> Option<(usize, usize)> {
        let start = self.speech_start? as usize - 1;
        let end = self.last_voiced? as usize;
        Some((start, end.max(start)))
    }

    /// The current voiced-frame threshold (dBFS).
    pub fn threshold_db(&self) -> f32 {
        let noise = self.noise_db.unwrap_or(self.config.min_level_db);
        (noise + self.config.margin_db).max(self.config.min_level_db)
    }

    /// Feeds one frame of [`FRAME_LEN`] samples (a shorter or longer frame works too, it counts
    /// as one frame).
    pub fn push_frame(&mut self, frame: &[f32]) -> VadEvent {
        if self.finished {
            return VadEvent::None;
        }
        self.frames += 1;
        let level = level_db(frame);
        let ms = |frames: u32| frames * FRAME_MS;
        if self.frames <= CALIBRATION_FRAMES {
            // The first moments only measure the background (the quietest frame), so a loud
            // room does not read as speech.
            self.noise_db = Some(self.noise_db.map_or(level, |n| n.min(level)));
            self.calibration_max = self.calibration_max.max(level);
            if self.frames == CALIBRATION_FRAMES {
                // A steady level is a hum or a fan (the background). One that jumps around is
                // the user already talking: then assume a quiet room.
                let min = self.noise_db.unwrap_or(level);
                if self.calibration_max - min > STEADY_RANGE_DB {
                    self.noise_db = Some(self.config.min_level_db - self.config.margin_db);
                }
            }
            if ms(self.frames) as f32 >= self.config.start_timeout_seconds * 1000.0 {
                self.finished = true;
                return VadEvent::TimedOut;
            }
            return VadEvent::None;
        }
        let voiced = level > self.threshold_db();
        if voiced {
            self.last_voiced = Some(self.frames);
        }
        if !voiced {
            // Follow the background: down quickly, up slowly (a loud room, a fan starting).
            self.noise_db = Some(match self.noise_db {
                None => level,
                Some(n) if level < n => 0.7 * n + 0.3 * level,
                Some(n) => 0.995 * n + 0.005 * level,
            });
        }
        if !self.in_speech {
            self.voiced_run = if voiced { self.voiced_run + 1 } else { 0 };
            if ms(self.voiced_run) >= self.config.min_speech_ms.max(FRAME_MS) {
                self.in_speech = true;
                self.silent_run = 0;
                self.speech_start = Some(self.frames.saturating_sub(self.voiced_run) + 1);
                return VadEvent::SpeechStarted;
            }
            if ms(self.frames) as f32 >= self.config.start_timeout_seconds * 1000.0 {
                self.finished = true;
                return VadEvent::TimedOut;
            }
            return VadEvent::None;
        }
        self.silent_run = if voiced { 0 } else { self.silent_run + 1 };
        if ms(self.silent_run) as f32 >= self.config.silence_seconds * 1000.0 {
            self.in_speech = false;
            self.finished = true;
            return VadEvent::SpeechEnded;
        }
        VadEvent::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(amplitude: f32) -> Vec<f32> {
        (0..FRAME_LEN).map(|i| if i % 2 == 0 { amplitude } else { -amplitude }).collect()
    }

    fn feed(vad: &mut Vad, amplitude: f32, ms: u32) -> Vec<VadEvent> {
        (0..ms / FRAME_MS)
            .map(|_| vad.push_frame(&frame(amplitude)))
            .filter(|e| *e != VadEvent::None)
            .collect()
    }

    #[test]
    fn level_of_known_signals() {
        assert!((level_db(&frame(1.0)) - 0.0).abs() < 0.01);
        assert!((level_db(&frame(0.1)) + 20.0).abs() < 0.01);
        assert!(level_db(&[]) < -100.0);
    }

    #[test]
    fn speech_then_silence_ends() {
        let mut vad = Vad::new(VadConfig::default());
        assert!(feed(&mut vad, 0.001, 500).is_empty());
        assert_eq!(feed(&mut vad, 0.2, 400), vec![VadEvent::SpeechStarted]);
        assert!(vad.in_speech());
        // Shorter than the silence limit: still talking.
        assert!(feed(&mut vad, 0.001, 1400).is_empty());
        // Speech resumes: the silence counter restarts.
        assert!(feed(&mut vad, 0.2, 200).is_empty());
        assert!(feed(&mut vad, 0.001, 1400).is_empty());
        assert_eq!(feed(&mut vad, 0.001, 200), vec![VadEvent::SpeechEnded]);
        assert!(!vad.in_speech());
        // Nothing more is reported afterwards.
        assert!(feed(&mut vad, 0.2, 400).is_empty());
    }

    #[test]
    fn nobody_speaks_times_out() {
        let config = VadConfig { start_timeout_seconds: 2.0, ..VadConfig::default() };
        let mut vad = Vad::new(config);
        assert!(feed(&mut vad, 0.001, 1900).is_empty());
        assert_eq!(feed(&mut vad, 0.001, 200), vec![VadEvent::TimedOut]);
    }

    #[test]
    fn a_click_is_not_speech() {
        let mut vad = Vad::new(VadConfig::default());
        feed(&mut vad, 0.001, 300);
        assert!(feed(&mut vad, 0.5, 60).is_empty()); // 3 frames < 120 ms
        assert!(feed(&mut vad, 0.001, 300).is_empty());
        assert!(!vad.in_speech());
    }

    #[test]
    fn quiet_sounds_below_the_floor_are_ignored() {
        let mut vad = Vad::new(VadConfig { start_timeout_seconds: 100.0, ..VadConfig::default() });
        // -60 dBFS "speech" over digital silence: below min_level_db (-50).
        assert!(feed(&mut vad, 0.0, 200).is_empty());
        assert!(feed(&mut vad, 0.001, 400).is_empty());
        assert!(!vad.in_speech());
    }

    #[test]
    fn steady_noise_is_not_speech_but_speech_over_it_is() {
        let mut vad = Vad::new(VadConfig::default());
        // A steady hum at about -30 dBFS: above the absolute floor, but it is the background.
        assert!(feed(&mut vad, 0.03, 1000).is_empty());
        assert!(!vad.in_speech());
        // Speech 20 dB above the hum.
        assert_eq!(feed(&mut vad, 0.3, 300), vec![VadEvent::SpeechStarted]);
    }

    #[test]
    fn speaking_from_the_first_moment_is_still_heard() {
        let mut vad = Vad::new(VadConfig::default());
        let mut events = Vec::new();
        for i in 0..100 {
            // Words: 160 ms loud, 60 ms quiet, over and over.
            let amplitude = if i % 11 < 8 { 0.3 } else { 0.002 };
            events.push(vad.push_frame(&frame(amplitude)));
        }
        assert!(events.contains(&VadEvent::SpeechStarted));
    }

    #[test]
    fn settings_come_from_the_config() {
        let config = VadConfig { silence_seconds: 0.5, min_speech_ms: 40, ..VadConfig::default() };
        let mut vad = Vad::new(config);
        feed(&mut vad, 0.001, 200);
        assert_eq!(feed(&mut vad, 0.3, 60), vec![VadEvent::SpeechStarted]);
        assert_eq!(feed(&mut vad, 0.001, 600), vec![VadEvent::SpeechEnded]);
    }
}

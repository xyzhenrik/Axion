//! Interleaved device audio to 16 kHz mono, the format Whisper takes.
//!
//! The resampler averages the input over each output sample's span (a box filter with
//! fractional edges). That is also the anti-aliasing low-pass when going down from 44.1 or
//! 48 kHz, and it needs no history beyond one running sum, so audio can be fed in chunks of any
//! size.

/// What Whisper expects.
pub const TARGET_RATE: u32 = 16_000;

/// Streaming downmix and resample to [`TARGET_RATE`].
#[derive(Debug)]
pub struct Resampler {
    channels: usize,
    /// Input samples per output sample.
    ratio: f64,
    /// Sum of the input (weighted) in the current output sample.
    acc: f64,
    /// Input weight collected for the current output sample (0..ratio).
    weight: f64,
    /// Samples of a frame that did not complete yet (when a chunk ends mid-frame).
    partial: Vec<f32>,
}

impl Resampler {
    /// A resampler for `channels` interleaved channels at `rate` Hz.
    pub fn new(rate: u32, channels: u16) -> Self {
        Self {
            channels: usize::from(channels.max(1)),
            ratio: f64::from(rate.max(1)) / f64::from(TARGET_RATE),
            acc: 0.0,
            weight: 0.0,
            partial: Vec::new(),
        }
    }

    /// Feeds interleaved samples; appends the 16 kHz mono result to `out`.
    pub fn push(&mut self, input: &[f32], out: &mut Vec<f32>) {
        let mut input = input;
        // Finish a frame left over from the last chunk first.
        if !self.partial.is_empty() {
            let missing = self.channels - self.partial.len();
            let take = missing.min(input.len());
            self.partial.extend_from_slice(&input[..take]);
            input = &input[take..];
            if self.partial.len() < self.channels {
                return;
            }
            let frame = std::mem::take(&mut self.partial);
            let mono = frame.iter().sum::<f32>() / self.channels as f32;
            self.push_mono(mono, out);
        }
        let mut frames = input.chunks_exact(self.channels);
        for frame in &mut frames {
            let mono = frame.iter().sum::<f32>() / self.channels as f32;
            self.push_mono(mono, out);
        }
        self.partial.extend_from_slice(frames.remainder());
    }

    fn push_mono(&mut self, x: f32, out: &mut Vec<f32>) {
        let mut avail = 1.0f64;
        loop {
            let need = self.ratio - self.weight;
            if avail < need - 1e-9 {
                self.acc += f64::from(x) * avail;
                self.weight += avail;
                return;
            }
            self.acc += f64::from(x) * need;
            out.push((self.acc / self.ratio) as f32);
            avail -= need;
            self.acc = 0.0;
            self.weight = 0.0;
            if avail <= 1e-9 {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, hz: f32, seconds: f32) -> Vec<f32> {
        (0..(rate as f32 * seconds) as usize)
            .map(|i| (2.0 * std::f32::consts::PI * hz * i as f32 / rate as f32).sin() * 0.5)
            .collect()
    }

    #[test]
    fn same_rate_passes_through() {
        let mut r = Resampler::new(16_000, 1);
        let input = sine(16_000, 440.0, 0.1);
        let mut out = Vec::new();
        r.push(&input, &mut out);
        assert_eq!(out.len(), input.len());
        for (a, b) in input.iter().zip(&out) {
            assert!((a - b).abs() < 1e-6);
        }
    }

    #[test]
    fn forty_eight_khz_gives_a_third_of_the_samples() {
        let mut r = Resampler::new(48_000, 1);
        let mut out = Vec::new();
        r.push(&sine(48_000, 300.0, 1.0), &mut out);
        assert_eq!(out.len(), 16_000);
    }

    #[test]
    fn forty_four_one_khz_keeps_the_duration() {
        let mut r = Resampler::new(44_100, 1);
        let mut out = Vec::new();
        r.push(&sine(44_100, 300.0, 2.0), &mut out);
        assert!((out.len() as i64 - 32_000).abs() <= 1, "{}", out.len());
    }

    #[test]
    fn dc_level_is_kept() {
        let mut r = Resampler::new(44_100, 1);
        let mut out = Vec::new();
        r.push(&vec![0.25; 44_100], &mut out);
        assert!(out.iter().all(|s| (s - 0.25).abs() < 1e-4));
    }

    #[test]
    fn stereo_is_averaged() {
        let mut r = Resampler::new(16_000, 2);
        let mut out = Vec::new();
        r.push(&[1.0, 0.0, 0.5, 0.5, -1.0, 1.0], &mut out);
        assert_eq!(out, vec![0.5, 0.5, 0.0]);
    }

    #[test]
    fn chunk_boundaries_do_not_matter() {
        let input: Vec<f32> = sine(48_000, 500.0, 0.5).iter().flat_map(|s| [*s, *s]).collect();
        let mut whole = Vec::new();
        Resampler::new(48_000, 2).push(&input, &mut whole);
        let mut pieces = Vec::new();
        let mut r = Resampler::new(48_000, 2);
        // Odd chunk sizes, so chunks end in the middle of a frame.
        for chunk in input.chunks(777) {
            r.push(chunk, &mut pieces);
        }
        assert_eq!(whole.len(), pieces.len());
        for (a, b) in whole.iter().zip(&pieces) {
            assert!((a - b).abs() < 1e-5);
        }
    }

    #[test]
    fn high_frequencies_are_attenuated_when_going_down() {
        let mut r = Resampler::new(48_000, 1);
        let mut out = Vec::new();
        // 15 kHz would alias into the speech band at 16 kHz without the low-pass.
        r.push(&sine(48_000, 15_000.0, 0.5), &mut out);
        let rms = (out.iter().map(|s| s * s).sum::<f32>() / out.len() as f32).sqrt();
        assert!(rms < 0.2, "{rms}");
    }
}

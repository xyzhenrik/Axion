//! What the Playlist's progress bar says about a running download: percentage, bytes and speed.
//! Pure state and formatting, fed by the download threads' progress events (no polling).

use axion_i18n::{tr, tr_fmt};
use axion_mediadl::Phase;

use crate::downloads::human_size;

/// Shortest span a speed is measured over (seconds): shorter ones are too noisy.
const SPEED_WINDOW: f64 = 0.5;
/// How much of the old speed stays when a new measurement arrives (0-1).
const SPEED_MEMORY: f64 = 0.6;

/// The progress of one download.
#[derive(Clone, Debug, PartialEq)]
pub struct Stat {
    pub phase: Phase,
    pub received: u64,
    pub total: Option<u64>,
    /// 0-1 when known (bytes for files, pieces for streams).
    pub fraction: Option<f32>,
    /// Bytes per second, smoothed (0 until measured).
    pub speed: f64,
    last_at: f64,
    last_bytes: u64,
}

impl Stat {
    /// A download that starts at time `now` (seconds, any origin).
    pub fn new(now: f64) -> Self {
        Self {
            phase: Phase::Preparing,
            received: 0,
            total: None,
            fraction: None,
            speed: 0.0,
            last_at: now,
            last_bytes: 0,
        }
    }

    /// A progress report at time `now`.
    pub fn update(&mut self, now: f64, p: &axion_mediadl::Progress) {
        self.phase = p.phase;
        self.total = p.total;
        self.fraction = p.fraction;
        if p.received < self.last_bytes {
            // Started over (a host that ignored the range).
            self.last_bytes = 0;
            self.speed = 0.0;
        }
        self.received = p.received;
        let span = now - self.last_at;
        if span >= SPEED_WINDOW {
            let measured = (p.received - self.last_bytes) as f64 / span;
            self.speed = if self.speed <= 0.0 {
                measured
            } else {
                SPEED_MEMORY * self.speed + (1.0 - SPEED_MEMORY) * measured
            };
            self.last_at = now;
            self.last_bytes = p.received;
        }
    }

    /// The bar's fill: `None` while it is indeterminate (preparing, joining, no size known).
    pub fn bar(&self) -> Option<f32> {
        match self.phase {
            Phase::Downloading => self.fraction.map(|f| f.clamp(0.0, 1.0)),
            _ => None,
        }
    }

    /// "45 % - 12.3 MB of 26.1 MB - 3.1 MB/s".
    pub fn text(&self) -> String {
        match self.phase {
            Phase::Preparing => tr("Preparing…").to_owned(),
            Phase::Merging => tr("Merging…").to_owned(),
            Phase::Downloading => {
                let mut parts: Vec<String> = Vec::new();
                if let Some(f) = self.fraction {
                    parts.push(tr_fmt!("{percent} %", percent = format!("{:.0}", f.clamp(0.0, 1.0) * 100.0)));
                }
                match self.total {
                    Some(total) => parts.push(tr_fmt!(
                        "{done} of {total}",
                        done = human_size(self.received as i64),
                        total = human_size(total as i64)
                    )),
                    None if self.received > 0 => parts.push(human_size(self.received as i64)),
                    None => {}
                }
                if self.speed >= 1.0 {
                    parts.push(tr_fmt!("{speed}/s", speed = human_size(self.speed as i64)));
                }
                if parts.is_empty() { tr("Downloading").to_owned() } else { parts.join(" - ") }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(phase: Phase, received: u64, total: Option<u64>) -> axion_mediadl::Progress {
        axion_mediadl::Progress {
            phase,
            received,
            total,
            fraction: total.map(|t| received as f32 / t as f32),
        }
    }

    #[test]
    fn a_file_reads_percent_bytes_and_speed() {
        let mut s = Stat::new(0.0);
        s.update(1.0, &progress(Phase::Downloading, 2 * 1024 * 1024, Some(8 * 1024 * 1024)));
        assert_eq!(s.bar(), Some(0.25));
        assert!(s.text().starts_with("25 % - 2.0 MB of 8.0 MB - 2.0 MB/s"), "{}", s.text());
    }

    #[test]
    fn the_speed_is_smoothed_and_waits_for_a_window() {
        let mut s = Stat::new(0.0);
        // Too soon after the start: no measurement yet.
        s.update(0.1, &progress(Phase::Downloading, 1_000_000, Some(10_000_000)));
        assert_eq!(s.speed, 0.0);
        s.update(1.0, &progress(Phase::Downloading, 1_000_000, Some(10_000_000)));
        assert!((s.speed - 1_000_000.0).abs() < 1.0);
        // A stall pulls it down by the share it moves, not at once.
        s.update(2.0, &progress(Phase::Downloading, 1_000_000, Some(10_000_000)));
        assert!((s.speed - 600_000.0).abs() < 1.0, "{}", s.speed);
    }

    #[test]
    fn a_stream_without_a_size_shows_its_pieces_and_bytes() {
        let mut s = Stat::new(0.0);
        s.update(
            1.0,
            &axion_mediadl::Progress {
                phase: Phase::Downloading,
                received: 3_000_000,
                total: None,
                fraction: Some(0.4),
            },
        );
        assert_eq!(s.bar(), Some(0.4));
        assert!(s.text().starts_with("40 % - 2.9 MB"), "{}", s.text());
    }

    #[test]
    fn preparing_and_joining_have_no_bar_and_no_numbers() {
        let mut s = Stat::new(0.0);
        assert_eq!((s.bar(), s.text()), (None, "Preparing…".to_owned()));
        s.update(1.0, &progress(Phase::Merging, 5, None));
        assert_eq!((s.bar(), s.text()), (None, "Merging…".to_owned()));
        // A size that never comes: plain "Downloading".
        s.update(
            2.0,
            &axion_mediadl::Progress { phase: Phase::Downloading, received: 0, total: None, fraction: None },
        );
        assert_eq!(s.text(), "Downloading");
    }

    #[test]
    fn a_restart_does_not_make_a_negative_speed() {
        let mut s = Stat::new(0.0);
        s.update(1.0, &progress(Phase::Downloading, 5_000_000, Some(10_000_000)));
        s.update(2.0, &progress(Phase::Downloading, 100, Some(10_000_000)));
        assert!(s.speed >= 0.0);
    }
}

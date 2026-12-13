//! Background rotation: which of the added backgrounds the start page shows when it cycles
//! through them (`home.background_rotation`). The choice is a function of the clock (hour, day)
//! or of a counter (new tab), never of random numbers, so every window agrees.

use axion_config::BackgroundRotation;

/// Seconds in the units the clock modes step by.
const HOUR: i64 = 3600;
const DAY: i64 = 86_400;

/// The index of the background to show out of `count`, or `None` when nothing rotates (rotation
/// is off, or there is no background).
///
/// - `local_secs`: the time as seconds since 1970-01-01 00:00 in the user's time zone (so a day
///   ends at local midnight).
/// - `slot`: the number of the start page tab, counted up as tabs open (`tab` mode).
///
/// With a single background the answer is always 0; the others cycle in the library's order.
pub fn pick(mode: BackgroundRotation, count: usize, local_secs: i64, slot: u64) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let n = count as i64;
    let index = match mode {
        // Not a pick among the added pictures: the built-in landscapes have their own (see
        // `landscapes::pick`).
        BackgroundRotation::Off | BackgroundRotation::Landscapes => return None,
        BackgroundRotation::Tab => (slot % count as u64) as i64,
        BackgroundRotation::Hour => local_secs.div_euclid(HOUR).rem_euclid(n),
        BackgroundRotation::Day => local_secs.div_euclid(DAY).rem_euclid(n),
    };
    Some(index as usize)
}

/// The opacity of a background that fades in `elapsed_ms` into a `fade_ms` cross-fade
/// (0 to 1); with no fade (or Reduce Motion, which passes 0) it is there at once.
pub fn fade_alpha(elapsed_ms: f32, fade_ms: u32) -> f32 {
    if fade_ms == 0 {
        return 1.0;
    }
    let t = (elapsed_ms / fade_ms as f32).clamp(0.0, 1.0);
    // Ease in and out.
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use BackgroundRotation::{Day, Hour, Off, Tab};

    #[test]
    fn off_and_empty_libraries_pick_nothing() {
        assert_eq!(pick(Off, 5, 123_456, 3), None);
        assert_eq!(pick(BackgroundRotation::Landscapes, 5, 123_456, 3), None);
        for mode in [Tab, Hour, Day] {
            assert_eq!(pick(mode, 0, 123_456, 3), None);
        }
    }

    #[test]
    fn a_single_background_is_always_the_one() {
        for mode in [Tab, Hour, Day] {
            for t in [0, 1, 3599, 3600, 86_399, 86_400, 1_800_000_000] {
                assert_eq!(pick(mode, 1, t, 7), Some(0));
            }
        }
    }

    #[test]
    fn tabs_count_through_the_library() {
        let picks: Vec<_> = (0..7).map(|slot| pick(Tab, 3, 0, slot)).collect();
        assert_eq!(picks, [Some(0), Some(1), Some(2), Some(0), Some(1), Some(2), Some(0)]);
    }

    #[test]
    fn the_hour_changes_on_the_hour_and_not_before() {
        assert_eq!(pick(Hour, 4, 3600 * 10, 0), Some(2));
        assert_eq!(pick(Hour, 4, 3600 * 10 + 3599, 0), Some(2));
        assert_eq!(pick(Hour, 4, 3600 * 11, 0), Some(3));
        assert_eq!(pick(Hour, 4, 3600 * 12, 0), Some(0));
        // Times before 1970 still land in range.
        assert_eq!(pick(Hour, 4, -1, 0), Some(3));
    }

    #[test]
    fn the_day_changes_at_local_midnight() {
        let day = 86_400;
        assert_eq!(pick(Day, 3, 5 * day, 0), Some(2));
        assert_eq!(pick(Day, 3, 6 * day - 1, 0), Some(2));
        assert_eq!(pick(Day, 3, 6 * day, 0), Some(0));
        // Two windows in the same time zone at the same moment agree; the local offset moves
        // the boundary: 23:30 UTC is already the next day at UTC+1.
        let utc = 5 * day + 23 * 3600 + 1800;
        assert_eq!(pick(Day, 3, utc, 0), Some(2));
        assert_eq!(pick(Day, 3, utc + 3600, 0), Some(0));
    }

    #[test]
    fn the_fade_runs_from_nothing_to_everything() {
        assert_eq!(fade_alpha(0.0, 600), 0.0);
        assert_eq!(fade_alpha(600.0, 600), 1.0);
        assert_eq!(fade_alpha(900.0, 600), 1.0);
        assert!((fade_alpha(300.0, 600) - 0.5).abs() < 1e-6);
        assert!(fade_alpha(100.0, 600) < fade_alpha(200.0, 600));
        // No fade (also Reduce Motion): there at once.
        assert_eq!(fade_alpha(0.0, 0), 1.0);
    }
}

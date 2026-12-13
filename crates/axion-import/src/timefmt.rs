//! ISO 8601 times for the history exports (UTC), without a date library.

/// Days since 1970-01-01 of a civil date (proleptic Gregorian; Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `2026-12-13T10:05:09Z` for unix seconds.
pub fn to_iso(unix: i64) -> String {
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", secs / 3600, secs % 3600 / 60, secs % 60)
}

/// Unix seconds of `2026-12-13T10:05:09Z`, `2026-12-13 10:05:09`, with fractions or a
/// `+01:00` offset, or of a plain number (seconds, milliseconds or microseconds).
pub fn from_iso(text: &str) -> Option<i64> {
    let text = text.trim();
    if let Ok(n) = text.parse::<i64>() {
        return Some(crate::text::guess_to_unix(n));
    }
    let (date, rest) = text.split_once(['T', 't', ' '])?;
    let mut d = date.split('-');
    let (y, m, day) =
        (d.next()?.parse::<i64>().ok()?, d.next()?.parse::<i64>().ok()?, d.next()?.parse::<i64>().ok()?);
    if d.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&day) {
        return None;
    }
    // Time, then an optional zone: Z, +hh:mm, -hh:mm, +hhmm.
    let split = rest.find(['Z', 'z', '+', '-']).unwrap_or(rest.len());
    let (time, zone) = rest.split_at(split);
    let time = time.split('.').next()?;
    let mut t = time.split(':');
    let (h, mi, s) = (
        t.next()?.parse::<i64>().ok()?,
        t.next().and_then(|v| v.parse::<i64>().ok()).unwrap_or(0),
        t.next().and_then(|v| v.parse::<i64>().ok()).unwrap_or(0),
    );
    if h > 23 || mi > 59 || s > 60 {
        return None;
    }
    let offset = match zone.as_bytes().first() {
        None | Some(b'Z' | b'z') => 0,
        Some(sign) => {
            let digits: String = zone[1..].chars().filter(char::is_ascii_digit).collect();
            let (oh, om) = match digits.len() {
                2 => (digits.parse::<i64>().ok()?, 0),
                4 => (digits[..2].parse::<i64>().ok()?, digits[2..].parse::<i64>().ok()?),
                _ => return None,
            };
            let magnitude = oh * 3600 + om * 60;
            if *sign == b'+' { magnitude } else { -magnitude }
        }
    };
    Some(days_from_civil(y, m, day) * 86_400 + h * 3600 + mi * 60 + s - offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_knows_zones() {
        assert_eq!(to_iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(to_iso(1_781_345_109), "2026-06-13T10:05:09Z");
        for t in [0, 1, 86_399, 951_782_400, 1_781_345_109, 4_102_444_800] {
            assert_eq!(from_iso(&to_iso(t)), Some(t), "{t}");
        }
        assert_eq!(from_iso("2026-06-13 12:05:09+02:00"), Some(1_781_345_109));
        assert_eq!(from_iso("2026-06-13T10:05:09.123Z"), Some(1_781_345_109));
        assert_eq!(from_iso("1781345109"), Some(1_781_345_109));
        assert_eq!(from_iso("garbage"), None);
        assert_eq!(from_iso("2026-13-01T00:00:00Z"), None);
    }
}
